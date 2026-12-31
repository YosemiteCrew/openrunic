//! The page of the reports: the dashboard, and below it the report of the visits.

use maud::html;
use openrunic_app_core::{Answer, Asked, Command, Link, Page, Visit};
use openrunic_i18n::say;
use openrunic_ui::{Button, ButtonVariant, Icon, Press};

use crate::visits::Filters;
use crate::{dashboard, visits};

/// The address of the page.
pub(crate) const REPORTS: &str = "/reports";

pub(crate) async fn show(visit: Visit, Asked(filters): Asked<Filters>) -> Answer {
    let t = visit.t;
    let (dashboard, visits) = tokio::join!(
        dashboard::section(&visit),
        visits::section(&visit, &filters),
    );
    let body = html! { (dashboard?) (visits?) };
    let file = visits::file(&visit, &filters);
    let export = say!(t, "reports.export");
    Ok(Page {
        tab: say!(t, "reports.page.title").to_owned(),
        description: say!(t, "reports.description").to_owned(),
        breadcrumb: vec![Link::new(say!(t, "reports.title"), "")],
        actions: Some(html! {
            (Button {
                label: export,
                variant: ButtonVariant::Secondary,
                icon: Some(Icon::Download),
                press: Press::Download(file.as_deref().unwrap_or(REPORTS)),
                // The report says why, where it would stand.
                disabled: file.is_none(),
                ..Button::default()
            })
        }),
        commands: Some(html! {
            @if let Some(file) = &file {
                (Command {
                    words: say!(t, "reports.export.keywords"),
                    ..Command::new("export", Icon::Download, export, Press::Download(file))
                })
            }
            (Command {
                words: say!(t, "reports.thisWeek.keywords"),
                ..Command::new(
                    "this-week",
                    Icon::CalendarRange,
                    say!(t, "reports.thisWeek"),
                    Press::Open(REPORTS),
                )
            })
        }),
        ..Page::new(say!(t, "reports.title"), body)
    })
}
