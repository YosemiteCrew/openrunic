//! The documents that are filed to a chart.

use std::cmp::Reverse;

use jiff::SignedDuration;
use maud::{Html, html};
use openrunic_api_inbox::documents::DocumentAnswer;
use openrunic_app_core::{Visit, format};
use openrunic_database::tables::registration::DocumentStatus;
use openrunic_i18n::{Language, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{Badge, BadgeTone, Card, Column, Table};

use crate::record::today;
use crate::words;

/// For how many days before it a page says that something runs out: long enough to ask for a new one at the next visit.
const NOTICE: i64 = 60;

pub(crate) fn panel(visit: &Visit, filed: &[DocumentAnswer]) -> Html {
    let t = visit.t;
    let today = today(visit);
    let mut newest_first: Vec<&DocumentAnswer> = filed.iter().collect();
    newest_first.sort_by_key(|document| Reverse(document.received_at));
    html! {
        (Card {
            title: say!(t, "chart.documents.title"),
            body: html! {
                (Table {
                    caption: say!(t, "chart.documents.caption"),
                    id: "documents",
                    rows: &newest_first,
                    row_id: &|document| format!("document-{}", document.id),
                    columns: &[
                        Column {
                            header: say!(t, "chart.documents.column.name"),
                            cell: &|document| html! {
                                span class="or-chart-cell__text" { (document.title) }
                                @if let Some(status) = words::document(document.status) {
                                    @let is_wrong = document.status == DocumentStatus::EnteredInError;
                                    @let tone = if is_wrong { BadgeTone::Danger } else { BadgeTone::Neutral };
                                    " " (Badge { label: t.text(status), tone, ..Badge::default() })
                                }
                            },
                            ..Column::default()
                        },
                        Column {
                            header: say!(t, "chart.documents.column.category"),
                            cell: &|document| html! {
                                @match words::document_kind(&document.category) {
                                    Some(kind) => (t.text(kind)),
                                    None => span class="or-mono" { (document.category) },
                                }
                            },
                            ..Column::default()
                        },
                        Column {
                            header: say!(t, "chart.documents.column.received"),
                            cell: &|document| html! { (format::date(t, document.received_at.day())) },
                            ..Column::default()
                        },
                        Column {
                            header: say!(t, "chart.documents.column.source"),
                            cell: &|document| html! { (t.text(words::document_source(document.source))) },
                            ..Column::default()
                        },
                        Column {
                            header: say!(t, "chart.documents.column.expiry"),
                            cell: &|document| expiry(t, document.expires_at.map(Instant::day), today),
                            ..Column::default()
                        },
                    ],
                })
            },
            ..Card::default()
        })
    }
}

/// When it runs out. What has run out, or soon does, says so in words and not by its colour alone.
fn expiry(t: Language, expires: Option<Day>, today: Day) -> Html {
    let Some(expires) = expires else {
        return html! { span class="or-caption" { (say!(t, "chart.documents.noExpiry")) } };
    };
    let date = format::date(t, expires);
    let left = expires.duration_since(*today);
    html! {
        @if left.is_negative() {
            (Badge { label: &say!(t, "chart.documents.expired", date = date), tone: BadgeTone::Danger, ..Badge::default() })
        } @else if left <= SignedDuration::from_hours(24 * NOTICE) {
            (Badge { label: &say!(t, "chart.documents.expires", date = date), ..Badge::default() })
        } @else {
            (date)
        }
    }
}
