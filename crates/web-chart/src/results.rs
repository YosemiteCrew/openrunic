//! What the lab has found, one row for each value.

use std::cmp::Reverse;

use futures_util::{StreamExt, TryStreamExt, stream};
use maud::{Html, html};
use openrunic_api_orders::path;
use openrunic_api_orders::results::{AnalyteAnswer, AnalyteQuery, ReportAnswer};
use openrunic_app_core::{Answer, Visit, format};
use openrunic_database::tables::clinical::ObservationStatus;
use openrunic_database::tables::orders::DiagnosticReportStatus;
use openrunic_i18n::{Language, say};
use openrunic_schema::Instant;
use openrunic_ui::{Badge, BadgeTone, Card, Column, Table};

use crate::reading::Measured;
use crate::words;

/// How many reports are asked for at once. Each needs a question of its own.
const AT_ONCE: usize = 8;

/// A report with everything that was measured for it.
pub(crate) struct Found {
    report: ReportAnswer,
    analytes: Vec<AnalyteAnswer>,
}

/// One row: a value, or a report that has none.
struct Line<'a> {
    report: &'a ReportAnswer,
    analyte: Option<&'a AnalyteAnswer>,
}

/// The reports with their values, the newest first.
pub(crate) async fn read(visit: &Visit, reports: &[ReportAnswer]) -> Answer<Vec<Found>> {
    let one = async |report: &ReportAnswer| {
        let analytes = visit
            .all(&path::analytes(report.id), &AnalyteQuery::default())
            .await?;
        Ok(Found {
            report: report.clone(),
            analytes,
        })
    };
    stream::iter(reports)
        .map(one)
        .buffered(AT_ONCE)
        .try_collect()
        .await
}

/// When a report is from: when the blood was drawn, or when the lab wrote it if nobody has noted that.
pub(crate) fn newest_first(reports: &mut [ReportAnswer]) {
    reports.sort_by_key(|report| Reverse(report.effective_at.unwrap_or(report.issued_at)));
}

/// Whether what it says holds. A report that was called off, or that belongs to somebody else, does not.
pub(crate) fn holds(report: &ReportAnswer) -> bool {
    !matches!(
        report.status,
        DiagnosticReportStatus::Cancelled | DiagnosticReportStatus::EnteredInError
    )
}

/// How many rows there are. A report without a value has one as well.
pub(crate) fn count(reports: &[ReportAnswer]) -> usize {
    reports
        .iter()
        .map(|report| report.analyte_count.max(1))
        .sum()
}

impl Found {
    fn lines(&self) -> impl Iterator<Item = Line<'_>> {
        let report = &self.report;
        let none = self.analytes.is_empty().then_some(Line {
            report,
            analyte: None,
        });
        let some = self.analytes.iter().map(move |analyte| Line {
            report,
            analyte: Some(analyte),
        });
        some.chain(none)
    }
}

impl Line<'_> {
    /// When the blood was drawn. One report can hold values of several hours, so each says its own.
    fn collected(&self) -> Option<Instant> {
        let at = self.analyte.map(|analyte| analyte.effective_at);
        at.or(self.report.effective_at)
    }

    /// What has to be known about a value that is not final: that it can still change, or that it does not count.
    fn caveat(&self) -> Option<openrunic_i18n::Message> {
        let status = self.analyte.map(|analyte| analyte.status);
        words::report(self.report.status).or_else(|| status.and_then(words::observation))
    }

    fn does_not_count(&self) -> bool {
        let status = self.analyte.map(|analyte| analyte.status);
        !holds(self.report)
            || matches!(
                status,
                Some(ObservationStatus::Cancelled | ObservationStatus::EnteredInError)
            )
    }
}

pub(crate) fn panel(t: Language, found: &[Found]) -> Html {
    let lines: Vec<Line> = found.iter().flat_map(Found::lines).collect();
    let columns = [
        Column {
            header: say!(t, "chart.results.column.analyte"),
            cell: &|line: &Line| {
                html! {
                    @if let Some(analyte) = line.analyte {
                        (analyte.display)
                        span class="or-caption or-chart-cell__sub" { (line.report.display) }
                    } @else {
                        (line.report.display)
                    }
                    @if let Some(caveat) = line.caveat() {
                        @let tone = if line.does_not_count() { BadgeTone::Danger } else { BadgeTone::Neutral };
                        (Badge { label: t.text(caveat), tone, ..Badge::default() })
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.results.column.code"),
            mono: true,
            cell: &|line| {
                html! {
                    @let code = line.analyte.and_then(|analyte| analyte.loinc_code.as_deref());
                    (code.unwrap_or(say!(t, "common.notRecorded")))
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.results.column.value"),
            numeric: true,
            cell: &|line| {
                html! {
                    @match line.analyte {
                        Some(analyte) => (Measured::from(analyte).text(t)),
                        // An image has no value but a text, and that may be all there is.
                        None => {
                            span class="or-chart-cell__text" { (line.report.narrative.as_deref().unwrap_or(say!(t, "chart.results.noValue"))) }
                            @if let Some(note) = &line.report.review_note {
                                span class="or-chart-cell__text" { strong { (say!(t, "results.note.label")) ": " } (note) }
                            }
                        }
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.results.column.range"),
            cell: &|line| {
                html! {
                    (line.analyte.map_or_else(
                        || say!(t, "common.notRecorded").to_owned(),
                        |analyte| Measured::from(analyte).normal(t),
                    ))
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.results.column.state"),
            cell: &|line| {
                html! {
                    @if let Some(analyte) = line.analyte {
                        @for (tone, label) in Measured::from(analyte).states(t) {
                            (Badge { label, tone, ..Badge::default() })
                        }
                    } @else {
                        (Badge { label: say!(t, "clinical.range.none"), ..Badge::default() })
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.results.column.collected"),
            cell: &|line| html! { (format::date(t, line.collected().map(Instant::day))) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.results.column.review"),
            cell: &|line| {
                html! {
                    @match line.report.reviewed_at {
                        Some(_) => (say!(t, "chart.results.signedOff")),
                        None => (say!(t, "chart.results.awaitingReview")),
                    }
                }
            },
            ..Column::default()
        },
    ];
    html! {
        (Card {
            title: say!(t, "chart.results.title"),
            body: html! {
                (Table {
                    caption: say!(t, "chart.results.caption"),
                    id: "results",
                    rows: &lines,
                    row_id: &|line| match line.analyte {
                        Some(analyte) => format!("result-{}", analyte.id),
                        None => format!("report-{}", line.report.id),
                    },
                    columns: &columns,
                })
            },
            ..Card::default()
        })
    }
}

/// Up to three values on the summary.
pub(crate) fn recent(t: Language, found: &[Found]) -> Html {
    let lines = found.iter().flat_map(Found::lines);
    let lines: Vec<_> = lines
        .filter(|line| !line.does_not_count())
        .take(3)
        .collect();
    html! {
        @if let Some(newest) = lines.first() {
            div class="or-chart-readings" {
                @for line in &lines {
                    @let day = format::date(t, line.collected().map(Instant::day));
                    @match line.analyte {
                        Some(analyte) => (Measured::from(analyte).readout(t, &day)),
                        None => p class="or-small" { (line.report.display) ", " (day) },
                    }
                }
            }
            p class="or-caption or-chart-item__meta" {
                (say!(t, "chart.summary.collected", when = format::moment(t, newest.collected().map(|at| *at))))
            }
        } @else {
            p class="or-body" { (say!(t, "chart.summary.noResults")) }
        }
    }
}
