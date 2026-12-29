//! The queue of results: what is in it, in which order it has to be read, and what of it is not on the page.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use maud::{Html, html};
use openrunic_api_core::{Direction, Flag, Ids, Page as Rows, Paging};
use openrunic_api_inbox::path::TASKS;
use openrunic_api_inbox::tasks::{TaskAnswer, TaskQuery};
use openrunic_api_orders::path;
use openrunic_api_orders::results::{Finding, ReportAnswer, ReportQuery};
use openrunic_app_core::format::{self, Range, Reading};
use openrunic_app_core::{Answer, FailureKind, Visit};
use openrunic_database::tables::Table;
use openrunic_database::tables::inbox::{TaskAssigneeType, TaskType};
use openrunic_database::tables::orders::{
    AbnormalFlag, DiagnosticReport, DiagnosticReportStatus as Status,
};
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, EmptyState, Icon, Press, Size,
};
use uuid::Uuid;

use crate::inbox::INBOX;
use crate::people::{self, Patients};
use crate::reading::written;
use crate::results::{Ask, Assignment, Shown};

/// As many rows as somebody looks through. A critical one is on the page however many there are.
const ROWS: usize = 100;

/// What waits to be looked at.
pub(crate) struct Queue {
    /// The reports on the page.
    pub(crate) rows: Vec<ReportAnswer>,
    /// How many of all of them nobody has signed yet. In the queue of everyone those in closed charts count as well.
    pub(crate) waiting: u64,
    /// How many there are, also beyond the page.
    total: u64,
    /// How many tasks ask for a report that did not come.
    missing: u64,
    /// How many more there are in charts that are closed to whoever is signed in: reports in the queue of everyone, and
    /// in the other queues the tasks that ask for one.
    closed: u64,
    /// How many of those reports nobody has signed yet. A task does not say it.
    closed_unsigned: Option<u64>,
    /// The tasks that ask whoever is signed in to look at a report.
    tasks: Vec<TaskAnswer>,
}

impl Queue {
    /// Puts the reports in the order in which they have to be read. What nobody has signed comes first, of that what
    /// is furthest from normal, and of what is equally far the newest.
    fn of(mut rows: Vec<ReportAnswer>) -> Self {
        rows.sort_by_key(|report| {
            let distance = match flag(report) {
                AbnormalFlag::Critical => 0,
                AbnormalFlag::Abnormal => 1,
                AbnormalFlag::Normal => 2,
            };
            (
                report.reviewed_at.is_some(),
                distance,
                Reverse(report.issued_at),
            )
        });
        let waits = |report: &&ReportAnswer| report.reviewed_at.is_none();
        let waiting = rows.iter().filter(waits).count();
        let critical = rows.iter().take(waiting);
        let critical = critical.filter(|report| flag(report) == AbnormalFlag::Critical);
        let shown = critical.count().max(ROWS);
        let total = rows.len() as u64;
        rows.truncate(shown);
        Self {
            rows,
            waiting: waiting as u64,
            total,
            missing: 0,
            closed: 0,
            closed_unsigned: None,
            tasks: Vec::new(),
        }
    }

    /// The tasks that ask whoever is signed in to look at this report.
    pub(crate) fn about(&self, report: Uuid) -> Vec<&TaskAnswer> {
        let about = |task: &&TaskAnswer| report_of(task) == Some(report);
        self.tasks.iter().filter(about).collect()
    }

    /// Those that can be signed together, without opening each one.
    pub(crate) fn batch(&self) -> impl Iterator<Item = &ReportAnswer> {
        self.rows.iter().filter(|report| is_for_a_batch(report))
    }
}

/// How far from normal a report is: what the laboratory says about all of it, or about its worst value when that is
/// further away.
///
/// The two can differ. A report that came without a flag of its own is normal as far as the API knows, and nobody would
/// look for the critical value in it.
pub(crate) fn flag(report: &ReportAnswer) -> AbnormalFlag {
    let worst = report
        .most_abnormal
        .as_ref()
        .map(|worst| worst.abnormal_flag);
    let flags = [Some(report.abnormal_flag), worst];
    [AbnormalFlag::Critical, AbnormalFlag::Abnormal]
        .into_iter()
        .find(|flag| flags.contains(&Some(*flag)))
        .unwrap_or(AbnormalFlag::Normal)
}

/// Whether a report can be signed together with others. Whatever is out of its range is read one at a time. So is what
/// is not final, because nobody is asked for a second signature when the rest of it comes, and a report with a gap: what
/// could not be measured is not in range. A report that is only a text has no range at all, and nobody knows what it
/// says before they have read it. That is so for a value in words as well, unless the laboratory has judged it.
pub(crate) fn is_for_a_batch(report: &ReportAnswer) -> bool {
    let is_final = report.status == Status::Final || was_corrected(report.status);
    let is_complete = is_final && report.unsettled_count == 0;
    report.reviewed_at.is_none() && is_complete && is_in_range(report)
}

/// Whether there are values in a report, and each of them is known to be in its range.
fn is_in_range(report: &ReportAnswer) -> bool {
    let is_judged = report.analyte_count > 0 && report.unjudged_count == 0;
    is_judged && flag(report) == AbnormalFlag::Normal
}

/// Whether the laboratory has changed a report that was final.
pub(crate) fn was_corrected(status: Status) -> bool {
    matches!(
        status,
        Status::Amended | Status::Corrected | Status::Appended
    )
}

/// Whether the laboratory does not stand by it any more.
pub(crate) fn was_taken_back(status: Status) -> bool {
    matches!(status, Status::Cancelled | Status::EnteredInError)
}

/// The report that a task asks somebody to look at.
pub(crate) fn report_of(task: &TaskAnswer) -> Option<Uuid> {
    let is_about_a_report = task.subject_type.as_deref() == Some(DiagnosticReport::NAME);
    task.subject_id.filter(|_| is_about_a_report)
}

/// The open tasks that ask whoever is signed in, or a team of theirs, to look at a report, and how many more of them are
/// in closed charts. The queue of everyone is not made of tasks.
pub(crate) async fn tasks(visit: &Visit, assignment: Assignment) -> Answer<(Vec<TaskAnswer>, u64)> {
    let assignee = match assignment {
        Assignment::Mine => TaskAssigneeType::User,
        Assignment::Team => TaskAssigneeType::Team,
        Assignment::Everyone => return Ok((Vec::new(), 0)),
    };
    let Some(me) = people::me(visit).await? else {
        return Ok((Vec::new(), 0));
    };
    let asked = TaskQuery {
        kind: Some(TaskType::Result),
        assignee_type: Some(assignee),
        inbox_for: Some(me),
        open: Some(Flag::True),
        ..TaskQuery::default()
    };
    // All of them. The API does not know which of these reports is critical, so a page of tasks could end before it.
    visit.all_open(TASKS, &asked).await
}

/// Asks the API for the queue.
pub(crate) async fn read(visit: &Visit, assignment: Assignment) -> Answer<Queue> {
    if assignment == Assignment::Everyone {
        return of_everyone(visit).await;
    }
    let (tasks, closed) = tasks(visit, assignment).await?;
    let asked: BTreeSet<Uuid> = tasks.iter().filter_map(report_of).collect();
    let ids: Vec<Uuid> = asked.into_iter().collect();
    let reports = reports(visit, &ids).await?;
    let came: BTreeSet<Uuid> = reports.iter().map(|report| report.id).collect();
    let is_missing =
        |task: &&TaskAnswer| report_of(task).is_none_or(|report| !came.contains(&report));
    Ok(Queue {
        missing: tasks.iter().filter(is_missing).count() as u64,
        closed,
        tasks,
        ..Queue::of(reports)
    })
}

/// The newest reports of the practice, and whatever waits, however old it is.
///
/// Nobody looks after everybody, so one closed chart would keep the critical results of all the others back.
async fn of_everyone(visit: &Visit) -> Answer<Queue> {
    let newest = ReportQuery {
        paging: Paging {
            page_size: 100,
            leave_out_closed: Some(Flag::True),
            ..Paging::default()
        },
        order: Direction::Desc,
        ..ReportQuery::default()
    };
    let newest: Rows<ReportAnswer> = visit.find(path::RESULTS, &newest).await?;
    // All that waits, and not only what the laboratory calls critical. A value in the rest of it can be as well.
    let waiting = ReportQuery {
        reviewed: Some(Flag::False),
        ..ReportQuery::default()
    };
    let (mut reports, closed_unsigned): (Vec<ReportAnswer>, _) =
        visit.all_open(path::RESULTS, &waiting).await?;
    let known: BTreeSet<Uuid> = reports.iter().map(|report| report.id).collect();
    let others = newest.data.into_iter();
    reports.extend(others.filter(|report| !known.contains(&report.id)));
    let queue = Queue::of(reports);
    Ok(Queue {
        // What is in a closed chart waits as well. "0 waiting" would say that somebody has looked at everything.
        waiting: queue.waiting + closed_unsigned,
        total: newest.page.total,
        closed: newest.left_out.unwrap_or_default(),
        closed_unsigned: Some(closed_unsigned),
        ..queue
    })
}

/// The reports with these identifiers, as far as whoever asks may read them. How many that are not is counted there.
///
/// The API keeps back all of them when one is in a chart that is closed to somebody. Then each is asked for by itself,
/// because the critical one may be among the others.
pub(crate) async fn reports(visit: &Visit, ids: &[Uuid]) -> Answer<Vec<ReportAnswer>> {
    let is_closed = |kind| matches!(kind, FailureKind::Forbidden | FailureKind::NotFound);
    let mut reports = Vec::new();
    for some in ids.chunks(100) {
        let asked = ReportQuery {
            ids: Some(Ids(some.to_vec())),
            ..ReportQuery::default()
        };
        match visit.all(path::RESULTS, &asked).await {
            Ok(found) => reports.extend::<Vec<ReportAnswer>>(found),
            Err(failure) if is_closed(failure.kind) => {
                for id in some {
                    match visit.get(&path::result(id)).await {
                        Ok(report) => reports.push(report),
                        Err(failure) if is_closed(failure.kind) => {}
                        Err(failure) => return Err(failure),
                    }
                }
            }
            Err(failure) => return Err(failure),
        }
    }
    Ok(reports)
}

/// The badge that says how far from normal a report or a value is.
pub(crate) fn flag_badge(t: Language, flag: AbnormalFlag) -> Html {
    let (tone, icon, label) = match flag {
        AbnormalFlag::Normal => (
            BadgeTone::Success,
            Icon::Check,
            say!(t, "results.flag.normal"),
        ),
        AbnormalFlag::Abnormal => (
            BadgeTone::Danger,
            Icon::TriangleAlert,
            say!(t, "results.flag.abnormal"),
        ),
        AbnormalFlag::Critical => (
            BadgeTone::Danger,
            Icon::OctagonAlert,
            say!(t, "results.flag.critical"),
        ),
    };
    html! { (Badge { label, tone, icon: Some(icon), ..Badge::default() }) }
}

/// The badge of what is marked and not out of its limits. It can be within them, because the laboratory knows more than
/// these, such as what the value was yesterday. Or there are none, as for a word such as "Positive".
pub(crate) fn marked_badge(t: Language) -> Html {
    html! {
        (Badge {
            label: say!(t, "results.reading.flagged"),
            tone: BadgeTone::Danger,
            icon: Some(Icon::TriangleAlert),
            ..Badge::default()
        })
    }
}

/// The badge of a report, or of a value in one, that is not simply final. It has the words of the chart, because a result
/// that is described in two ways is misread.
pub(crate) fn status_badge(t: Language, status: Status) -> Html {
    let words: Message = match status {
        Status::Final => return Html::default(),
        Status::Registered => message!("chart.resultStatus.registered"),
        Status::Partial => message!("chart.resultStatus.partial"),
        Status::Preliminary => message!("chart.resultStatus.preliminary"),
        Status::Amended => message!("chart.resultStatus.amended"),
        Status::Corrected => message!("chart.resultStatus.corrected"),
        Status::Appended => message!("chart.resultStatus.appended"),
        Status::Cancelled => message!("chart.resultStatus.cancelled"),
        Status::EnteredInError => message!("chart.resultStatus.enteredInError"),
    };
    let tone = if was_taken_back(status) {
        BadgeTone::Danger
    } else {
        BadgeTone::Neutral
    };
    html! { (Badge { label: t.text(words), tone, ..Badge::default() }) }
}

/// How far from normal a report is, and what has to be known about it when it is not simply final. One that was taken
/// back is not far from anything, and one without a flag is not known to be near when it has no values, or has one that
/// nobody has judged.
pub(crate) fn badges(t: Language, report: &ReportAnswer) -> Html {
    let flag = flag(report);
    let is_known = flag != AbnormalFlag::Normal || is_in_range(report);
    let worst = report.most_abnormal.as_ref();
    let worst = worst.map(|worst| measured(worst, worst.unit.as_deref().unwrap_or_default()));
    let worst = worst.map(|worst| worst.range());
    let is_out = matches!(worst, Some(Range::Above | Range::Below));
    html! {
        @if is_known && !was_taken_back(report.status) {
            @if flag == AbnormalFlag::Abnormal && !is_out {
                (marked_badge(t))
            } @else {
                (flag_badge(t, flag))
            }
            " "
        }
        (status_badge(t, report.status)) " "
    }
}

/// The badge of a report that somebody has signed.
pub(crate) fn signed_badge(t: Language) -> Html {
    html! {
        (Badge { label: say!(t, "results.signedBadge"), icon: Some(Icon::Check), ..Badge::default() })
    }
}

/// The list with what is on it, and with what is not. `open` is the report beside it.
pub(crate) fn draw(
    visit: &Visit,
    queue: &Queue,
    patients: &Patients,
    shown: Shown,
    open: Option<Uuid>,
) -> Html {
    let t = visit.t;
    if queue.rows.is_empty() && queue.missing == 0 && queue.closed == 0 {
        return nothing(t, shown);
    }
    let count = queue.rows.len() as u64;
    html! {
        (Card {
            overline: say!(t, "results.queue.overline"),
            title: say!(t, "results.queue.title"),
            tone: CardTone::Cream,
            id: "queue",
            body: html! {
                @if !queue.rows.is_empty() {
                    ul class="or-results__list" aria-label=(say!(t, "results.queue.title")) data-arrows {
                        @for report in &queue.rows {
                            (row(visit, report, patients, shown, open == Some(report.id)))
                        }
                    }
                }
                p class="or-caption or-results__count" {
                    // The numbers are those of the API. What is on the page says how much of it somebody sees.
                    @if count < queue.total {
                        (counted!(
                            t,
                            "results.list.windowOne",
                            "results.list.windowOther",
                            count,
                            total = t.number(queue.total),
                        ))
                    } @else {
                        (counted!(t, "results.list.countOne", "results.list.countOther", count))
                    }
                }
                @if queue.missing > 0 {
                    p class="or-caption or-results__count" {
                        strong {
                            (counted!(
                                t,
                                "results.list.missingOne",
                                "results.list.missingOther",
                                queue.missing,
                            ))
                        }
                    }
                }
                @if queue.closed > 0 {
                    p class="or-caption or-results__count" {
                        strong {
                            @if let Some(unsigned) = queue.closed_unsigned {
                                (counted!(
                                    t,
                                    "results.list.closedOne",
                                    "results.list.closedOther",
                                    queue.closed,
                                ))
                                " "
                                (say!(t, "results.list.closedUnsigned", count = t.number(unsigned)))
                            } @else {
                                (counted!(
                                    t,
                                    "results.list.closedTaskOne",
                                    "results.list.closedTaskOther",
                                    queue.closed,
                                ))
                            }
                        }
                        " "
                        (say!(t, "common.closed.charts.who"))
                    }
                }
            },
            ..Card::default()
        })
    }
}

/// What an empty queue says. Only the one of everyone knows that nothing waits at all: a report comes into the others when
/// a task asks for it, and nobody has to make one.
fn nothing(t: Language, shown: Shown) -> Html {
    let is_of_everyone = shown.is_of_everyone();
    let (title, message) = if is_of_everyone {
        (
            say!(t, "results.list.empty.title"),
            say!(t, "results.list.empty.message"),
        )
    } else {
        (
            say!(t, "results.list.unasked.title"),
            say!(t, "results.list.unasked.message"),
        )
    };
    html! {
        (EmptyState {
            title,
            message,
            icon: Some(Icon::FlaskConical),
            action: Some(html! {
                @if !is_of_everyone {
                    (Button {
                        label: say!(t, "results.list.unasked.action"),
                        press: Press::Open(&Shown::of_everyone().address()),
                        ..Button::default()
                    })
                    " "
                }
                (Button {
                    label: say!(t, "results.list.empty.action"),
                    variant: if is_of_everyone {
                        ButtonVariant::default()
                    } else {
                        ButtonVariant::Secondary
                    },
                    icon: Some(Icon::Inbox),
                    press: Press::Open(INBOX),
                    ..Button::default()
                })
            }),
        })
    }
}

fn row(
    visit: &Visit,
    report: &ReportAnswer,
    patients: &Patients,
    shown: Shown,
    is_open: bool,
) -> Html {
    let t = visit.t;
    let patient = patients.find(report.patient_id);
    let performer = report.performing_lab_name.as_deref();
    let reported = say!(
        t,
        "results.row.reported",
        at = format::recent_moment(t, *report.issued_at, visit.now),
        performer = performer.unwrap_or(say!(t, "results.notRecorded"))
    );
    html! {
        li class="or-result-row" id={ "result-" (report.id) } data-selected=[is_open.then_some("true")] {
            a class="or-result-row__open" href=(shown.open(report.id).address())
                aria-current=[is_open.then_some("true")] {
                span class="or-result-row__head" {
                    span class="or-result-row__patient" {
                        @match patient {
                            Some(patient) => { (patient.name.listing()) }
                            None => { (say!(t, "inbox.list.unnamedPatient")) }
                        }
                    }
                    " "
                    @if let Some(patient) = patient {
                        span class="or-mono or-muted" { (format::mrn(&patient.mrn)) }
                    }
                }
                " "
                span class="or-result-row__panel" { (report.display) }
                " "
                span class="or-small or-result-row__headline" { (headline(t, report)) }
                " "
                span class="or-small or-muted" { (reported) }
            }
            " "
            span class="or-result-row__flags" {
                (badges(t, report))
                @if report.reviewed_at.is_some() {
                    (signed_badge(t))
                } @else {
                    (Button {
                        label: &say!(t, "results.row.sign", panel = report.display),
                        variant: ButtonVariant::Secondary,
                        size: Size::Small,
                        icon: Some(Icon::PenLine),
                        press: Press::Open(&shown.asking(report.id, Ask::Sign).address()),
                        ..Button::default()
                    })
                }
            }
        }
    }
}

fn measured<'a>(finding: &'a Finding, unit: &'a str) -> Reading<'a> {
    let text = finding.value_text.as_deref();
    Reading {
        label: &finding.display,
        value: finding.value_number,
        text: text.or(finding.value_code.as_deref()),
        code: finding.interpretation_code.as_deref(),
        unit,
        low: finding.reference_low,
        high: finding.reference_high,
        said: None,
    }
}

/// The one line that says why a report is where it is in the queue.
fn headline(t: Language, report: &ReportAnswer) -> String {
    if let Some(worst) = &report.most_abnormal {
        let unit = written(worst.unit.as_deref());
        let reading = measured(worst, &unit);
        // Words are not above or below anything.
        let reading = if reading.value.is_none() && reading.text.is_some() {
            format!("{} {unit}", reading.value(t)).trim().to_owned()
        } else {
            reading.sentence(t)
        };
        return say!(
            t,
            "results.row.outOfRange",
            label = worst.display,
            reading = reading
        );
    }
    if report.unsettled_count > 0 {
        return counted!(
            t,
            "results.row.unsettledOne",
            "results.row.unsettledOther",
            report.unsettled_count as u64
        );
    }
    // A report can be out of range as a whole although each of its values is within its limits.
    let is_normal = report.abnormal_flag == AbnormalFlag::Normal && !was_taken_back(report.status);
    if is_normal && report.unjudged_count > 0 {
        return counted!(
            t,
            "results.row.unjudgedOne",
            "results.row.unjudgedOther",
            report.unjudged_count as u64
        );
    }
    if report.analyte_count > 0 && is_normal {
        return counted!(
            t,
            "results.row.allInRangeOne",
            "results.row.allInRangeOther",
            report.analyte_count as u64
        );
    }
    let attached = || say!(t, "results.row.reportAttached").to_owned();
    report.narrative.clone().unwrap_or_else(attached)
}
