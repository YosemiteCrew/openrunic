//! One report with everything that has to be read before somebody signs it.

use maud::{Html, html};
use openrunic_api_orders::orders::OrderAnswer;
use openrunic_api_orders::path;
use openrunic_api_orders::results::{AnalyteAnswer, AnalyteQuery, EarlierValue, ReportAnswer};
use openrunic_app_core::format::{self, Range, Reading as Measured};
use openrunic_app_core::{Answer, Visit};
use openrunic_database::tables::clinical::ObservationStatus;
use openrunic_database::tables::orders::{AbnormalFlag, DiagnosticReportStatus};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, Column, Icon, Press, Size, Table,
};
use uuid::Uuid;

use crate::people::{self, Patients};
use crate::queue::{badges, flag_badge, signed_badge, status_badge, was_corrected, was_taken_back};
use crate::results::{Ask, Shown};

/// Where a next order is written. It belongs to another area.
const NEW_ORDER: &str = "/orders/new";

/// A report, its values, and who has to do with it.
pub(crate) struct Reading {
    pub(crate) report: ReportAnswer,
    /// What was measured. `None` when the values did not come.
    analytes: Option<Vec<AnalyteAnswer>>,
    ordered_by: String,
    signed_by: String,
}

/// Asks the API for a report and for what belongs to it. Only the report itself has to come.
pub(crate) async fn read(visit: &Visit, id: Uuid) -> Answer<Reading> {
    let report: ReportAnswer = visit.get(&path::result(id)).await?;
    let values = path::analytes(id);
    let analytes = visit.all(&values, &AnalyteQuery::default()).await.ok();
    let ordered_by = match report.service_request_id {
        None => people::clinician(visit, None).await,
        Some(order) => match visit.get::<OrderAnswer>(&path::order(order)).await {
            Ok(order) => people::clinician(visit, Some(order.ordered_by_id)).await,
            Err(_) => say!(visit.t, "results.reading.unnamed").to_owned(),
        },
    };
    let signed_by = if report.reviewed_at.is_some() {
        people::clinician(visit, report.reviewed_by_id).await
    } else {
        String::new()
    };
    Ok(Reading {
        report,
        analytes,
        ordered_by,
        signed_by,
    })
}

impl Reading {
    /// How many values the report has that are not on the page.
    fn unshown(&self) -> usize {
        let shown = self.analytes.as_ref().map_or(0, Vec::len);
        self.report.analyte_count.saturating_sub(shown)
    }

    /// Whether everything in it is on the page. Whoever signs has seen all of it, or cannot sign.
    pub(crate) fn is_complete(&self) -> bool {
        self.analytes.is_some() && self.unshown() == 0
    }

    /// When it was corrected, if that is after somebody had signed it. Then the name stands under something that its
    /// owner has not seen.
    ///
    /// A signature is the last change as well, and its time comes from another clock. So it has to be a minute later.
    fn changed_since(&self) -> Option<Instant> {
        let report = &self.report;
        let later = report.updated_at.duration_since(*report.reviewed_at?);
        (was_corrected(report.status) && later.as_mins() > 0).then_some(report.updated_at)
    }
}

/// The report beside the queue.
pub(crate) fn draw(visit: &Visit, reading: &Reading, patients: &Patients, shown: Shown) -> Html {
    let t = visit.t;
    let report = &reading.report;
    html! {
        (Card {
            overline: say!(t, "results.reading.overline"),
            title: &report.display,
            tone: CardTone::Cream,
            id: "reading",
            class: "or-reading",
            body: html! {
                (head(visit, reading, patients))
                @if let Some(narrative) = &report.narrative {
                    p class="or-body or-reading__narrative" { (narrative) }
                }
                (values(t, reading, shown))
            },
            footer: Some(html! {
                div class="or-cluster" {
                    @if let Some(at) = report.reviewed_at {
                        (signed_badge(t))
                        span class="or-small" {
                            (say!(
                                t,
                                "results.reading.signedAtBy",
                                at = format::moment_without_year(t, *at),
                                clinician = reading.signed_by,
                            ))
                        }
                        @if let Some(at) = reading.changed_since() {
                            strong class="or-small" {
                                (say!(
                                    t,
                                    "results.reading.lastChanged",
                                    at = format::moment_without_year(t, *at),
                                ))
                            }
                        }
                    } @else {
                        (steps(t, reading, shown))
                    }
                }
            }),
            ..Card::default()
        })
    }
}

/// Whose report it is, when it was taken and came back, and who asked for it.
fn head(visit: &Visit, reading: &Reading, patients: &Patients) -> Html {
    let t = visit.t;
    let report = &reading.report;
    let performer = report.performing_lab_name.as_deref();
    let performer = performer.unwrap_or(say!(t, "results.notRecorded"));
    let reported = format::moment_without_year(t, *report.issued_at);
    html! {
        div class="or-reading__head" {
            p class="or-body" {
                @match patients.find(report.patient_id) {
                    Some(patient) => {
                        (patient.name.full()) " "
                        span class="or-mono" { (format::mrn(&patient.mrn)) }
                        (say!(
                            t,
                            "results.reading.born",
                            birthDate = format::date(t, patient.birth_date),
                        ))
                    }
                    None => { (say!(t, "inbox.list.unnamedPatient")) }
                }
            }
            div class="or-cluster" {
                (badges(t, report))
                span class="or-small" {
                    @match report.effective_at {
                        Some(at) => {
                            (say!(
                                t,
                                "results.reading.collected",
                                collected = format::moment_without_year(t, *at),
                                reported = reported,
                                performer = performer,
                            ))
                        }
                        None => {
                            (say!(
                                t,
                                "results.reading.reported",
                                reported = reported,
                                performer = performer,
                            ))
                        }
                    }
                }
            }
            p class="or-small or-muted" {
                (say!(
                    t,
                    "results.reading.orderedBy",
                    clinician = reading.ordered_by,
                    today = format::date(t, Instant::from(visit.now).day()),
                ))
            }
        }
    }
}

/// The table of what was measured, or that it did not come, or that not all of it did.
fn values(t: Language, reading: &Reading, shown: Shown) -> Html {
    let Some(analytes) = &reading.analytes else {
        return html! {
            div class="or-cluster" {
                p class="or-small" { (say!(t, "results.reading.valuesFailed")) }
                (Button {
                    label: say!(t, "common.tryAgain"),
                    variant: ButtonVariant::Secondary,
                    size: Size::Small,
                    icon: Some(Icon::RotateCcw),
                    press: Press::Open(&shown.open(reading.report.id).address()),
                    ..Button::default()
                })
            }
        };
    };
    let unshown = reading.unshown();
    let rows: Vec<Row<'_>> = analytes.iter().map(Row::of).collect();
    html! {
        @if !rows.is_empty() {
            (Table {
                caption: &say!(t, "results.reading.caption", panel = reading.report.display),
                id: "values",
                rows: &rows,
                row_id: &|row| format!("value-{}", row.analyte.id),
                columns: &[
                    Column {
                        header: say!(t, "results.reading.column.analyte"),
                        cell: &|row| html! {
                            span class="or-stack-tight" {
                                span { (row.analyte.display) } " "
                                span class="or-mono or-muted" { (row.analyte.code) }
                            }
                        },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "results.reading.column.value"),
                        numeric: true,
                        cell: &|row| html! { (row.value(t)) },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "results.reading.column.range"),
                        cell: &|row| html! { (row.normal(t)) },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "results.reading.column.state"),
                        cell: &|row| row.state(t),
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "results.reading.column.previous"),
                        cell: &|row| html! { (row.previous(t)) },
                        ..Column::default()
                    },
                ],
            })
        }
        @if unshown > 0 {
            p class="or-caption" {
                strong {
                    (counted!(
                        t,
                        "results.reading.moreAnalytesOne",
                        "results.reading.moreAnalytesOther",
                        unshown as u64,
                    ))
                }
                " " (say!(t, "results.reading.valuesIncomplete"))
            }
        }
    }
}

/// A unit the way people write it, and nothing where there is none.
pub(crate) fn written(unit: Option<&str>) -> String {
    unit.map(format::unit).unwrap_or_default()
}

/// A value as it stands in the table.
struct Row<'a> {
    analyte: &'a AnalyteAnswer,
    /// The value in words or as a code, when there is no number: a culture, a presence.
    words: Option<&'a String>,
    unit: String,
}

impl<'a> Row<'a> {
    fn of(analyte: &'a AnalyteAnswer) -> Self {
        let words = analyte.value_text.as_ref().or(analyte.value_code.as_ref());
        Self {
            analyte,
            words: words.filter(|_| analyte.value_number.is_none()),
            unit: written(analyte.unit.as_deref()),
        }
    }

    fn measured(&self) -> Measured<'_> {
        Measured {
            label: &self.analyte.display,
            value: self.analyte.value_number,
            unit: &self.unit,
            low: self.analyte.reference_low,
            high: self.analyte.reference_high,
        }
    }

    /// The value with its unit. Without one it is no reading, and where there is no value the unit says nothing.
    fn value(&self, t: Language) -> String {
        let value = self.measured().value(t);
        match (self.analyte.value_number, self.words) {
            (None, None) => value,
            (_, words) => format!("{} {}", words.unwrap_or(&value), self.unit)
                .trim()
                .to_owned(),
        }
    }

    /// What is normal: the limits, or what the laboratory says in words.
    fn normal(&self, t: Language) -> String {
        let limits = self.words.is_none().then(|| self.measured().normal(t));
        let said = || self.analyte.reference_range_text.clone();
        let nobody_knows = || say!(t, "results.reading.noRange").to_owned();
        limits.flatten().or_else(said).unwrap_or_else(nobody_knows)
    }

    /// The state of the value. A report can be in each of them as well, and has the same words for it.
    fn status(&self) -> DiagnosticReportStatus {
        match self.analyte.status {
            ObservationStatus::Registered => DiagnosticReportStatus::Registered,
            ObservationStatus::Preliminary => DiagnosticReportStatus::Preliminary,
            ObservationStatus::Final => DiagnosticReportStatus::Final,
            ObservationStatus::Amended => DiagnosticReportStatus::Amended,
            ObservationStatus::Corrected => DiagnosticReportStatus::Corrected,
            ObservationStatus::Cancelled => DiagnosticReportStatus::Cancelled,
            ObservationStatus::EnteredInError => DiagnosticReportStatus::EnteredInError,
        }
    }

    /// What has to be known about a value that is not final, and how far from normal it is. One that was taken back is
    /// not far from anything.
    fn state(&self, t: Language) -> Html {
        let status = self.status();
        html! {
            span class="or-reading__state" {
                (status_badge(t, status)) " "
                @if !was_taken_back(status) { (self.distance(t)) }
            }
        }
    }

    /// Where the value is, and what the laboratory says about it when that is more than the limits tell.
    fn distance(&self, t: Language) -> Html {
        let flag = self.analyte.abnormal_flag;
        if self.words.is_some() {
            return flag_badge(t, flag);
        }
        let measured = self.measured();
        let range = measured.range();
        let is_out = matches!(range, Range::Above | Range::Below);
        html! {
            (Badge {
                label: measured.word(t),
                tone: range.tone(),
                text_only: true,
                ..Badge::default()
            })
            " "
            @if flag == AbnormalFlag::Critical {
                (flag_badge(t, flag))
            } @else if flag == AbnormalFlag::Abnormal && !is_out {
                // The laboratory knows more than the two limits, such as what the value was yesterday.
                (Badge {
                    label: say!(t, "results.reading.flagged"),
                    tone: BadgeTone::Danger,
                    icon: Some(Icon::TriangleAlert),
                    ..Badge::default()
                })
            }
        }
    }

    /// What it was before, the newest first.
    fn previous(&self, t: Language) -> String {
        let before = self.analyte.previous.iter();
        let before: Vec<String> = before.map(|value| self.before(t, value)).collect();
        if before.is_empty() {
            say!(t, "results.reading.noPrior").to_owned()
        } else {
            before.join(", ")
        }
    }

    fn before(&self, t: Language, earlier: &EarlierValue) -> String {
        let words = earlier.value_text.as_ref().or(earlier.value_code.as_ref());
        let value = match (earlier.value_number, words) {
            (Some(number), _) => number.to_string(),
            (None, Some(words)) => words.clone(),
            (None, None) => say!(t, "common.notRecorded").to_owned(),
        };
        // Beside a value of today in another unit a bare number is a mistake that nobody notices.
        let unit = earlier.unit.as_ref();
        let unit = unit.filter(|_| earlier.unit != self.analyte.unit);
        let unit = written(unit.map(String::as_str));
        let value = format!("{value} {unit}").trim().to_owned();
        let at = t.short_date_without_year(*earlier.effective_at.day());
        say!(t, "results.reading.prior", value = value, at = at)
    }
}

/// What can be done with a report that nobody has signed.
fn steps(t: Language, reading: &Reading, shown: Shown) -> Html {
    let id = reading.report.id;
    let is_unread = !reading.is_complete();
    html! {
        (Button {
            label: say!(t, "results.reading.sign"),
            icon: Some(Icon::PenLine),
            press: Press::Open(&shown.asking(id, Ask::Sign).address()),
            disabled: is_unread,
            ..Button::default()
        })
        (Button {
            label: say!(t, "results.reading.signWithNote"),
            variant: ButtonVariant::Secondary,
            icon: Some(Icon::MessageSquare),
            press: Press::Open(&shown.asking(id, Ask::Note).address()),
            disabled: is_unread,
            ..Button::default()
        })
        (Button {
            label: say!(t, "results.reading.followUp"),
            variant: ButtonVariant::Ghost,
            icon: Some(Icon::CirclePlus),
            press: Press::Open(NEW_ORDER),
            ..Button::default()
        })
    }
}
